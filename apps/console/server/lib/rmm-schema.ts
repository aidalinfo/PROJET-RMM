// Branchement sur le schéma `rmm` des services Rust (tâche `server-core`) : journaux d'audit
// (`rmm.audit_log` par organisation, `rmm.instance_audit_log` pour l'instance, ADR 0011) et listes d'IP
// par organisation (`rmm.ip_allowlist_entries`).
//
// Rôle PostgreSQL (issue #22, ADR 0031) : chaque `pool` reçu ici est celui des tables du parc (rôle
// `rmm_console_data`, `RMM_DATA_DATABASE_URL`), jamais celui du schéma `auth`. rmm-server est propriétaire
// de ces tables ; un déclencheur, une règle ou une vue qu'il y poserait s'exécute avec les droits du rôle
// qui écrit ou lit, et ce rôle-là n'a aucun droit sur les comptes.
//
// Les tables appartiennent aux migrations Rust. Tant qu'elles n'existent pas dans la base, la console
// garde ses repli (journal structuré pour l'audit, aucune restriction par organisation) ; dès qu'elles
// existent, elle les utilise.
//
// Détection NON FIGÉE : seule la PRÉSENCE est mémorisée. En compose, la console démarre souvent avant
// que rmm-server ait appliqué ses migrations ; une absence constatée à ce moment ne doit pas envoyer
// l'audit au repli pour toute la vie du processus. Tant que la table manque, chaque usage la recherche
// de nouveau (une requête `to_regclass`, sans accès disque) ; dès qu'elle est là, plus de recherche.

import type { Pool } from 'pg'

// `schema` n'est paramétrable que pour les tests (schéma absent, puis créé en cours de vie) ; la console
// utilise toujours `rmm`. Identifiant interne, jamais une entrée utilisateur : vérifié quand même.

import type { AuditEntry, AuditSink } from './audit'
import type { OrgIpAllowlist } from './ip-filter'

/**
 * La table existe-t-elle ? Un schéma présent mais inaccessible au rôle est une ERREUR, jamais une
 * absence : prise pour « absente », elle ouvrirait la console (pas de liste d'IP, aucune session IA).
 * C'est le cas du rôle `rmm` (schéma auth) à qui l'on donnerait par erreur les tables du parc
 * (`RMM_DATA_DATABASE_URL` manquante, issue #22). PostgreSQL 17 refuse déjà `to_regclass` sans `USAGE`
 * (test-roles.sh, étape 3) ; le contrôle explicite couvre un serveur qui rendrait NULL.
 */
async function tableExists(pool: Pool, qualified: string): Promise<boolean> {
  const schema = qualified.split('.')[0] ?? ''
  const res = await pool.query<{ exists: boolean; usable: boolean }>(
    `select to_regclass($1) is not null as "exists",
            coalesce((select has_schema_privilege(n.oid, 'USAGE') from pg_catalog.pg_namespace n where n.nspname = $2), true) as "usable"`,
    [qualified, schema],
  )
  const row = res.rows[0]
  if (row?.usable === false) {
    throw new Error(`schéma ${schema} inaccessible à ce rôle PostgreSQL : RMM_DATA_DATABASE_URL doit viser le rôle rmm_console_data (ADR 0031)`)
  }
  return row?.exists === true
}

function checkSchema(schema: string): string {
  if (!/^[a-z_][a-z0-9_]*$/.test(schema)) throw new Error(`nom de schéma invalide : ${schema}`)
  return schema
}

/**
 * Sonde de présence d'une table : mémorise la présence, jamais l'absence (redemandée à chaque appel).
 * Les appels simultanés partagent la même requête. « Absente » seulement si `to_regclass` rend NULL :
 * une erreur de requête (base injoignable, droits…) est journalisée et REMONTE à l'appelant. Le filtre
 * IP en fait un 503 ; elle ne vaut jamais « pas de liste » (ce serait ouvrir la console).
 */
export function presenceProbe(pool: Pool, qualified: string): () => Promise<boolean> {
  let present = false
  let pending: Promise<boolean> | null = null
  return async () => {
    if (present) return true
    pending ??= tableExists(pool, qualified)
      .catch((error: unknown) => {
        console.error('[rmm-schema] présence de la table indéterminée', qualified, error)
        throw error
      })
      .finally(() => {
        pending = null
      })
    present = await pending
    return present
  }
}

/** Colonnes communes aux deux journaux (`rmm.audit_log` et `rmm.instance_audit_log`, ADR 0011). */
function auditColumns(entry: AuditEntry): unknown[] {
  return [
    entry.occurredAt,
    entry.actor.kind ?? 'user',
    entry.actor.kind === 'system' ? (entry.actor.system ?? 'system') : (entry.actor.userId ?? entry.actor.email ?? 'unknown'),
    entry.action,
    entry.target.type,
    entry.target.id,
    entry.result === 'success' || entry.result === 'denied' ? entry.result : entry.details.error === 'FORBIDDEN' || entry.details.error === 'UNAUTHORIZED' ? 'denied' : 'failure',
    entry.ip || null,
    JSON.stringify({ ...entry.details, actorEmail: entry.actor.email }),
  ]
}

/**
 * Audit dans le schéma `rmm` quand ses tables existent :
 * - une action d'ORGANISATION va dans `rmm.audit_log` (cloisonné par organisation, C5) ;
 * - une action de COMPTE (connexion, mot de passe, double authentification, administration des
 *   utilisateurs : `organizationId` nul) va dans `rmm.instance_audit_log`, le journal de l'instance
 *   (ADR 0011), lu par l'administrateur de l'instance (`GET /api/v1/instance/audit`). Jamais l'inverse :
 *   une entrée d'organisation n'atterrit pas dans le journal de l'instance, ni l'inverse.
 * Chaque table a sa propre sonde de présence. Tant que la table visée manque (rmm-server pas encore
 * migré), ou si sa présence ne peut être établie (erreur de base, déjà journalisée par la sonde),
 * l'entrée va au puits de repli plutôt que d'être perdue.
 */
export function createRmmAuditSink(pool: Pool, fallback: AuditSink, schema = 'rmm'): AuditSink {
  const orgTable = `${checkSchema(schema)}.audit_log`
  const instanceTable = `${checkSchema(schema)}.instance_audit_log`
  const orgAvailable = presenceProbe(pool, orgTable)
  const instanceAvailable = presenceProbe(pool, instanceTable)
  return {
    async record(entry: AuditEntry) {
      const toOrg = !!entry.organizationId
      let tablePresent = false
      try {
        tablePresent = await (toOrg ? orgAvailable() : instanceAvailable())
      } catch {
        // Erreur déjà journalisée par la sonde : l'entrée est gardée par le puits de repli.
        tablePresent = false
      }
      if (!tablePresent) {
        await fallback.record(entry)
        return
      }
      if (toOrg) {
        await pool.query(
          `insert into ${orgTable} (organization_id, occurred_at, actor_kind, actor_id, action, target_kind, target_id, outcome, source_ip, details)
           values ($1, $2, $3, $4, $5, $6, $7, $8, $9::inet, $10::jsonb)`,
          [entry.organizationId, ...auditColumns(entry)],
        )
      } else {
        await pool.query(
          `insert into ${instanceTable} (occurred_at, actor_kind, actor_id, action, target_kind, target_id, outcome, source_ip, details)
           values ($1, $2, $3, $4, $5, $6, $7, $8::inet, $9::jsonb)`,
          auditColumns(entry),
        )
      }
    },
  }
}

/**
 * Listes d'IP par organisation lues dans `rmm.ip_allowlist_entries`, avec la règle de
 * `evaluate_allowlist` (crates/server-core/src/ip.rs) : aucune entrée → `null` (non restreinte) ;
 * des entrées mais toutes expirées → `[]` (fermée) ; sinon les plages encore valides.
 */
export function createRmmOrgIpAllowlist(pool: Pool, schema = 'rmm'): OrgIpAllowlist & { detect(): Promise<boolean> } {
  const table = `${checkSchema(schema)}.ip_allowlist_entries`
  const detect = presenceProbe(pool, table)
  return {
    enabled: true,
    detect,
    async allowedCidrs(organizationId) {
      if (!(await detect())) return null
      const res = await pool.query<{ cidr: string; active: boolean }>(
        `select cidr::text as cidr, (expires_at is null or expires_at > now()) as active from ${table}
          where organization_id = $1`,
        [organizationId],
      )
      // Aucune entrée : organisation non restreinte. Toutes expirées : liste vide, donc fermée.
      if (res.rows.length === 0) return null
      return res.rows.filter((r) => r.active).map((r) => r.cidr)
    },
  }
}

/** Organisation lisible par un agent IA : la personne en est membre ET l'accès des agents IA y est activé. */
export interface AiAccessOrganization {
  id: string
  name: string
  /** Rôle de la personne dans l'organisation (`member.role`). */
  role: string
}

/**
 * Réglage « Accès des agents IA » par organisation (spec MCP §4.1), table `rmm.org_ai_access` des services
 * Rust : une ligne `enabled` = accès activé ; aucune ligne = désactivé (défaut). Tant que la table n'existe
 * pas (rmm-server pas encore migré), AUCUNE organisation n'est lisible. Une erreur de base remonte : le
 * jeton n'est alors pas émis (échec fermé). rmm-server revérifie l'accès à chaque appel d'outil.
 *
 * Deux requêtes, chacune sous son rôle : les adhésions dans `auth` (`authPool`, rôle `rmm`), le réglage
 * dans `rmm` (`dataPool`, rôle `rmm_console_data`). Aucune jointure entre les deux schémas (issue #22).
 */
export function createAiAccessReader(authPool: Pool, schema = 'rmm', dataPool: Pool = authPool) {
  const table = `${checkSchema(schema)}.org_ai_access`
  const present = presenceProbe(dataPool, table)
  return {
    /** Organisations de `userId` dont l'accès des agents IA est activé, dans l'ordre d'adhésion. */
    async enabledOrganizations(userId: string): Promise<AiAccessOrganization[]> {
      if (!(await present())) return []
      const members = await authPool.query<AiAccessOrganization>(
        `select m."organizationId" as "id", o."name", m."role"
           from "member" m
           join "organization" o on o."id" = m."organizationId"
          where m."userId" = $1 and m."disabledAt" is null
          order by m."createdAt" asc, m."organizationId" asc`,
        [userId],
      )
      if (members.rows.length === 0) return []
      const enabled = await dataPool.query<{ org_id: string }>(
        `select org_id from ${table} where enabled and org_id = any($1::text[])`,
        [members.rows.map((m) => m.id)],
      )
      const open = new Set(enabled.rows.map((r) => r.org_id))
      return members.rows.filter((m) => open.has(m.id))
    },
  }
}

export type AiAccessReader = ReturnType<typeof createAiAccessReader>

/**
 * Ce qui reste du parc d'une organisation et la ferait survivre à sa suppression (issue #90, écart E25) :
 * - `machines` : machines non retirées (un agent connu est admis sur sa seule clé) ;
 * - `deployments` : déploiements planifiés ou en cours (le planificateur les exécute sans regarder
 *   l'organisation) ; `agent_update_campaigns` : campagnes de mise à jour en cours ;
 * - `enrollment_tokens` : jetons d'enrôlement utilisables ; `agent_download_links` : liens APK non échus ;
 *   `agent_download_pages` : page publique de téléchargement activée.
 * Une table absente (rmm-server pas encore migré) ne retient rien. Chaque requête filtre sur
 * l'organisation demandée (C1) : figé par le test C3 de la console.
 */
const REMNANT_QUERIES: readonly [kind: string, table: string, where: string][] = [
  ['machines', 'machines', 'deleted_at is null'],
  ['deployments', 'deployments', `status in ('scheduled', 'running')`],
  ['agent_update_campaigns', 'agent_update_campaigns', `status = 'running'`],
  ['enrollment_tokens', 'enrollment_tokens', 'revoked_at is null and expires_at > now() and use_count < max_uses'],
  ['agent_download_links', 'agent_download_links', 'expires_at > now()'],
  ['agent_download_pages', 'agent_download_pages', 'enabled'],
]

export function createOrgRemnantsReader(pool: Pool, schema = 'rmm') {
  const tables = REMNANT_QUERIES.map(([kind, table, where]) => {
    const qualified = `${checkSchema(schema)}.${table}`
    return { kind, sql: `select exists (select 1 from ${qualified} where organization_id = $1 and ${where}) as found`, present: presenceProbe(pool, qualified) }
  })
  return {
    /** Sortes de ressources qui restent à `organizationId` (vide : l'organisation peut être supprimée). */
    async remnants(organizationId: string): Promise<string[]> {
      const found: string[] = []
      for (const t of tables) {
        if (!(await t.present())) continue
        const res = await pool.query<{ found: boolean }>(t.sql, [organizationId])
        if (res.rows[0]?.found) found.push(t.kind)
      }
      return found
    },
  }
}

export type OrgRemnantsReader = ReturnType<typeof createOrgRemnantsReader>

/**
 * Sessions de dépannage visuel d'un agent IA (ADR 0022, issue #105), lues dans `rmm.ai_action_request`
 * que tient rmm-server. Tant qu'un agent IA tient le clavier et la souris d'un poste pour une personne,
 * la console de cette personne ne modifie rien (garde de `auth.ts`) : le poste piloté est peut-être
 * celui où la console est ouverte. Même règle que `ai_desktop::refuse_while_ai_session` côté Rust, qui
 * lit son registre en mémoire ; la console lit la base, ce qui la rend plus prudente, jamais moins :
 * - une demande `desktop_session` en cours de validation (`approving`) compte déjà comme ouverte ;
 * - une session validée compte jusqu'à sa fermeture (`session_closed_at`) ou, si rmm-server a été
 *   redémarré sans la fermer, jusqu'à l'échéance que reprend son planificateur (`SWEPT`,
 *   crates/server-core/src/repo/ai_actions.rs : validation + durée + 1 minute).
 *
 * Requête par personne dans TOUTES ses organisations, comme côté Rust : la personne est la même sur le
 * poste piloté, quelle que soit l'organisation active de sa console. Table absente (rmm-server pas encore
 * migré) : aucune session ne peut exister. Erreur de base : elle remonte, la garde refuse (échec fermé).
 */
export function createAiSessionReader(pool: Pool, schema = 'rmm') {
  const table = `${checkSchema(schema)}.ai_action_request`
  const present = presenceProbe(pool, table)
  return {
    /** Une session de dépannage visuel d'un agent IA est-elle ouverte (ou en ouverture) pour `userId` ? */
    async openFor(userId: string): Promise<boolean> {
      if (!(await present())) return false
      const res = await pool.query<{ open: boolean }>(
        `select exists (
           select 1 from ${table}
            where requested_by = $1 and kind = 'desktop_session'
              and (status = 'approving'
                   or (status = 'approved' and session_closed_at is null
                       and decided_at + make_interval(mins => coalesce(duration_minutes, 30) + 1) > now()))
         ) as "open"`,
        [userId],
      )
      return res.rows[0]?.open === true
    },
  }
}

export type AiSessionReader = ReturnType<typeof createAiSessionReader>
