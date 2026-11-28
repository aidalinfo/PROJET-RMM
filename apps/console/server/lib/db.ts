// Connexions PostgreSQL de la console : toutes passent par `createPool`, qui fixe le schéma des tables
// Better Auth.
//
// Better Auth (Kysely) nomme ses tables sans schéma : sans `search_path` explicite, elles iraient dans le
// premier schéma du chemin de recherche du rôle (`"$user", public`). Avec le rôle `rmm` de la pile compose,
// c'était `rmm` si rmm-server avait déjà créé son schéma, `public` sinon : un résultat qui dépendait de
// l'ordre de démarrage (recette du 2026-11-28, défaut B). Le schéma est désormais fixé ici, pour la
// migration comme pour l'exécution. Les tables des services Rust restent nommées avec leur schéma
// (`rmm.audit_log`…, rmm-schema.ts) et ne dépendent pas du chemin de recherche.

import pg from 'pg'

/** Schéma des tables Better Auth (comptes, sessions, organisations, membres, invitations, facturation). */
export const AUTH_SCHEMA = 'auth'

/** Nom de schéma sûr à écrire dans du SQL (pas de guillemets, pas d'injection). */
export function checkSchemaName(schema: string): string {
  if (!/^[a-z_][a-z0-9_]{0,62}$/.test(schema)) throw new Error(`nom de schéma invalide : ${schema}`)
  return schema
}

/**
 * Pool sur `databaseUrl` dont toutes les connexions ont `search_path = auth`. `schema` n'est changé que
 * par les tests (un schéma par scénario dans la base partagée du job).
 */
export function createPool(databaseUrl: string, max: number, schema: string = AUTH_SCHEMA): pg.Pool {
  return new pg.Pool({ connectionString: databaseUrl, max, options: `-c search_path=${checkSchemaName(schema)}` })
}
