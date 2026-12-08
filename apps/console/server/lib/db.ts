// Connexions PostgreSQL de la console : toutes passent par `createPool`, qui fixe le schéma des tables
// Better Auth.
//
// Better Auth (Kysely) nomme ses tables sans schéma : sans `search_path` explicite, elles iraient dans le
// premier schéma du chemin de recherche du rôle (`"$user", public`). Avec le rôle `rmm` de la pile compose,
// c'était `rmm` si rmm-server avait déjà créé son schéma, `public` sinon : un résultat qui dépendait de
// l'ordre de démarrage (recette du 2026-11-28, défaut B). Le schéma est désormais fixé ici, pour la
// migration comme pour l'exécution. Les tables des services Rust restent nommées avec leur schéma
// (`rmm.audit_log`…, rmm-schema.ts) et ne dépendent pas du chemin de recherche.
//
// Deux rôles PostgreSQL (issue #22, ADR 0031) : `DATABASE_URL` (rôle `rmm`) pour le schéma `auth` ;
// `RMM_DATA_DATABASE_URL` (rôle `rmm_console_data`, sans aucun droit sur `auth`) pour le schéma `rmm`. Le
// rôle `rmm` ne touche JAMAIS un objet du schéma `rmm` : rmm-server en est propriétaire (groupe
// `rmm_data`) et pourrait y poser un déclencheur, une règle ou une vue qui s'exécuterait avec les droits
// de la console, donc sur les comptes.

import pg from 'pg'

/** Schéma des tables Better Auth (comptes, sessions, organisations, membres, invitations, facturation). */
export const AUTH_SCHEMA = 'auth'

/** Nom de schéma sûr à écrire dans du SQL (pas de guillemets, pas d'injection). */
export function checkSchemaName(schema: string): string {
  if (!/^[a-z_][a-z0-9_]{0,62}$/.test(schema)) throw new Error(`nom de schéma invalide : ${schema}`)
  return schema
}

/**
 * URL du rôle des tables du parc (`RMM_DATA_DATABASE_URL`). Absente (développement, tests, installation
 * pas encore mise à jour), la console reprend `DATABASE_URL` : avec les rôles de `roles.sql`, le rôle
 * `rmm` n'a alors plus accès au schéma `rmm` (audit au repli, liste d'IP en 503 : échec fermé).
 */
export function dataDatabaseUrl(env: Record<string, string | undefined>, databaseUrl: string): string {
  return env.RMM_DATA_DATABASE_URL?.trim() || databaseUrl
}

/**
 * Pool du schéma `rmm` (rôle `rmm_console_data`). Chemin de recherche réduit à `pg_catalog` : toutes ses
 * requêtes nomment leurs tables avec leur schéma, et aucun nom non qualifié ne doit se résoudre dans un
 * schéma que rmm-server peut écrire.
 */
export function createDataPool(databaseUrl: string, max: number): pg.Pool {
  return new pg.Pool({ connectionString: databaseUrl, max, options: '-c search_path=pg_catalog' })
}

/**
 * Pool sur `databaseUrl` dont toutes les connexions ont `search_path = auth`. `schema` n'est changé que
 * par les tests (un schéma par scénario dans la base partagée du job).
 */
export function createPool(databaseUrl: string, max: number, schema: string = AUTH_SCHEMA): pg.Pool {
  return new pg.Pool({ connectionString: databaseUrl, max, options: `-c search_path=${checkSchemaName(schema)}` })
}
