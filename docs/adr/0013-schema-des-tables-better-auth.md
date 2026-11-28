# ADR 0013 — Schéma des tables Better Auth : `auth`, fixé par la console

- **Statut :** acceptée
- **Date :** 28 novembre 2026
- **Points du CDC :** §4.5, §7.4 (B1 à B3), §7.3 (E2, E6) ; recette `docs/recette/installation-restauration-vm-linux.md`, défaut B

## Contexte

La répétition d'installation sur VM Debian (commit `8a7cf72`) a trouvé les tables Better Auth dans le
schéma `rmm`, alors que la documentation les annonçait dans `public`. Cause, confirmée par le code :

- `db:migrate` (`apps/console/server/scripts/migrate.ts`) et la console à l'exécution passaient par un
  `pg.Pool` sans `search_path`. Better Auth (Kysely) nomme ses tables sans schéma : elles allaient dans le
  premier schéma existant du chemin de recherche par défaut, `"$user", public`.
- Le rôle applicatif s'appelle `rmm` (`deploy/compose/postgres/10-rmm-role.sh`), et rmm-server crée au
  démarrage le schéma `rmm` (`CREATE SCHEMA IF NOT EXISTS rmm`, `crates/server-core/src/db.rs`), dont le
  rôle `rmm` est propriétaire. `"$user"` désigne donc ce schéma dès qu'il existe.
- `rmm-server` et `console-migrate` ne dépendent que de `db` (`deploy/compose/docker-compose.yml`) et
  démarrent ensemble. Si rmm-server passe d'abord, les tables vont dans `rmm`, sinon dans `public`.
- À l'exécution, la console résolvait les noms par le même chemin (`rmm` puis `public`).
- Les services Rust n'en dépendent pas : leurs connexions fixent `search_path = rmm` et ne lisent aucune
  table Better Auth. Les requêtes de la console sur les tables Rust sont qualifiées (`rmm.audit_log`…).
- La sauvegarde (`pg_dump` de toute la base) n'en dépend pas non plus. Le contrôle « base vide » de
  `restaurer.sh` comptait les tables de `public` et `rmm`.

## Options

1. **`rmm`.** C'est probablement ce qu'ont aujourd'hui l'instance de recette et toute pile où rmm-server
   a gagné la course. Mais `rmm` appartient aux migrations sqlx de rmm-server : `schema_tables()` et les
   tests `db_migrations.rs` et `c3_etancheite.rs` attendent la liste exacte des tables de ce schéma, et
   y ajouter les tables d'un autre composant brouillerait ce méta-test. Il y aurait aussi un risque de
   collision de noms à terme (une table `session` du bureau distant, par exemple). Enfin, un futur
   « vider le schéma `rmm` » emporterait les comptes.
2. **`public`.** C'est ce qu'annonçait la documentation. C'est le schéma par défaut de tout rôle et de
   toute extension, sans propriétaire applicatif clair, et ce n'est pas plus explicite que l'état fautif.
3. **Schéma dédié `auth` (retenu).** Un schéma, un propriétaire logique : la console et ses migrations
   Better Auth. Pas de collision avec `rmm`, frontière lisible dans `psql` et dans un vidage. Le rôle
   `rmm`, propriétaire de la base, peut le créer sans être superutilisateur.

## Décision

- `apps/console/server/lib/db.ts` : `AUTH_SCHEMA = 'auth'` et `createPool()`, dont chaque connexion a
  `search_path = auth` (paramètre `options` de libpq). Tous les pools de la console passent par là :
  serveur Nitro, `db:migrate`, amorçage de dev, CLI d'administration. Le chemin ne contient que `auth`,
  donc une table Better Auth ne peut plus être lue ou créée ailleurs par accident.
- `db:migrate` :
  1. crée le schéma `auth` ;
  2. déplace dans `auth` (`ALTER TABLE … SET SCHEMA`) toute table Better Auth trouvée dans `public` ou
     `rmm`. La liste des tables vient de `getAuthTables` sur les options réelles, plugins compris. Les
     données, index (dont l'index unique de la facturation), contraintes et clés étrangères suivent ;
  3. une table présente dans deux schémas est refusée (`AmbiguousAuthTablesError`), sans rien modifier :
     la migration ne choisit pas entre deux copies ;
  4. les étapes 1 à 3 forment une transaction, sous verrou consultatif propre à la console ;
  5. puis `getMigrations` crée ce qui manque, dans `auth`.
- `restaurer.sh` compte aussi les tables de `auth` dans son contrôle « base vide ». Une sauvegarde
  antérieure (tables dans `public` ou `rmm`) se restaure telle quelle ; le `db:migrate` du démarrage
  suivant les déplace.

## Test réel

`apps/console/tests/integration/auth-schema.spec.ts`, job `console-integration` de `checks.yml` (vrai
PostgreSQL ; 7 tests verts au run `r_z6mv1xaqtcig36kx`). Le rôle du job ne peut pas créer de base : chaque
scénario joue dans ses propres schémas (cible, « public », « rmm »), passés à `migrate` à la place de
`auth`, `public` et `rmm`. Le démarrage de rmm-server y est simulé par la création de son schéma et de
deux tables.

- `db:migrate` avant rmm-server, puis l'inverse : dans les deux cas, toutes les tables Better Auth sont
  dans le schéma cible et aucune ailleurs ; un second passage ne crée et ne déplace rien ; à l'exécution,
  une écriture de Better Auth arrive dans le schéma cible. Constat au passage : l'introspection de
  `getMigrations` (Better Auth 1.7.28) suit le `search_path` ; des tables homonymes dans un autre schéma
  ne l'empêchent pas de créer les siennes ;
- instance existante, tables dans « public » avec des données (utilisateur, organisation, membre) : tout
  est déplacé, les données et la clé étrangère sont conservées, l'index unique de la facturation suit ;
- instance existante, tables dans « rmm » (cas de la recette) : déplacées, tables de rmm-server intactes ;
- table présente dans « public » et « rmm » : refus, rien de modifié, schéma cible non créé (transaction
  annulée).

Le chemin réel (`auth`, avec le vrai schéma `rmm` des migrations Rust appliquées par `cli.spec.ts`) est
celui de toutes les autres suites d'intégration de la console, qui passent par `createPool`.

## Conséquences

- Documentation : `docs/exploitation/installation.md` (§ 1, § 6, § 10, § 13), `sauvegarde.md` (§ 1),
  `apps/console/README.md`.
- Une instance en place passe à `auth` à sa prochaine montée de version, sans intervention, sauf dans le
  cas d'une table présente en double (procédure dans installation.md § 13).
- Non vérifié sur une vraie instance existante (VM de recette) : le déplacement est prouvé sur des bases
  construites par le test avec l'ancien `db:migrate`, pas sur un volume de production.
