# ADR 0031 — Rôles PostgreSQL distincts pour la console et rmm-server

- **Statut :** acceptée
- **Date :** 7 décembre 2026, révisée le 8 décembre 2026 (contre-revue `071226`, voir « Révision »)
- **Points du CDC :** §7.5, S8, S11 ; issue #22 (audit `291126`) ; complète l'ADR 0013

## Contexte

Dans l'installation Compose, console, `console-migrate`, `console-admin` et rmm-server se connectaient
tous avec le rôle `rmm`, propriétaire de la base (`deploy/compose/docker-compose.yml`,
`postgres/10-rmm-role.sh`). L'ADR 0013 sépare les schémas (`auth` pour Better Auth, `rmm` pour le parc)
mais pas les droits : un rmm-server compromis (il est exposé à tout le parc sur l'écouteur agents) lisait
les empreintes de mot de passe, les sessions et les rôles des membres du schéma `auth`.

Accès réels, relevés dans le code : rmm-server ne lit **aucune** table de `auth` (il vérifie les jetons
par le JWKS de la console, en HTTP) ; la console lit et écrit une dizaine de tables de `rmm` (audit,
liste d'IP, jetons d'enrôlement, groupes, accès des agents IA, facturation).

## Options

1. **Deux rôles complets** (correctif de l'audit) : `rmm_server` propriétaire de `rmm`, `rmm_console`
   propriétaire de `auth` avec des `GRANT` table par table sur `rmm`. Protège aussi `rmm` d'une console
   compromise, mais chaque nouvelle requête de la console sur `rmm` demande un `GRANT` et son test, et la
   migration des propriétés est plus lourde.
2. **rmm-server isolé de `auth`** : la console garde `rmm` ; rmm-server reçoit son propre rôle, sans
   aucun droit sur `auth`.
3. **Risque accepté**, documenté.

## Décision

Option 2, choisie par le commanditaire le 7 décembre 2026.

- `rmm_data` (NOLOGIN) est propriétaire du schéma `rmm` et de son contenu.
- `rmm` (console) reste propriétaire de la base et du schéma `auth`. ~~Il devient membre de `rmm_data`.~~
  Révisé le 8 décembre 2026 : `rmm` n'a plus aucun droit sur le schéma `rmm` (voir « Révision »).
- `rmm_server` (rmm-server) est membre de `rmm_data` seulement, et chaque session agit en `rmm_data`
  (`ALTER ROLE rmm_server SET role = 'rmm_data'`) : les tables que créent ses migrations appartiennent à
  `rmm_data`, donc restent accessibles à la console (rôle `rmm_console_data`), sans rien changer au code
  Rust.
- `postgres/roles.sql`, idempotent, est appliqué en superutilisateur par le service `db-roles` à chaque
  `docker compose up`, avant rmm-server et `console-migrate`. Il traite aussi une installation existante
  (tout au nom de `rmm`) et une base restaurée.
- Nouveau secret `RMM_DB_SERVER_PASSWORD` : `generate-secrets.sh` l'ajoute à un `.env` existant,
  `restaurer.sh` à une configuration restaurée qui ne l'a pas.

## Révision du 8 décembre 2026 : la console touche `rmm` sous un autre rôle

La contre-revue `071226` (issue #22, rouverte) a montré que la première version se contournait.
`rmm_server` agit en `rmm_data`, **propriétaire** des tables du schéma `rmm`. Or la console écrivait dans
ces tables (`rmm.audit_log`, `rmm.instance_audit_log`, à chaque action auditée, connexion refusée
comprise) avec le rôle `rmm`, propriétaire de `auth`. Une fonction de déclencheur `SECURITY INVOKER` (le
défaut) s'exécute avec les droits du rôle qui écrit : un rmm-server compromis posait un déclencheur sur
`rmm.audit_log`, provoquait une tentative de connexion, et sa fonction lisait `auth.account`,
`auth.session`, `auth."twoFactor"` ou écrivait dans `auth`. Même effet par une règle, une valeur par
défaut, un index sur expression, une politique de sécurité de ligne ou une vue substituée à une table
lue par la console.

Principe retenu : **le rôle qui touche `auth` ne lit ni n'écrit jamais un objet dont `rmm_data` est
propriétaire**, et le rôle qui touche `rmm` n'a rien de plus que `rmm_data`.

- Nouveau rôle `rmm_console_data` (LOGIN), membre de `rmm_data`, **aucun** droit sur `auth` ni
  appartenance à `rmm`. La console l'utilise pour toutes ses requêtes sur le schéma `rmm` : audit,
  listes d'IP, accès des agents IA, sessions de dépannage IA, reliquats d'une organisation, et dans la CLI
  d'administration les groupes, jetons d'enrôlement, listes d'IP et leur audit. URL dans
  `RMM_DATA_DATABASE_URL` ; nouveau secret `RMM_DB_CONSOLE_DATA_PASSWORD` (`generate-secrets.sh`,
  `restaurer.sh`). Son pool a `search_path = pg_catalog` : aucun nom non qualifié ne se résout dans un
  schéma que rmm-server peut écrire.
- `rmm` perd son appartenance à `rmm_data` et tout droit sur le schéma `rmm` (`roles.sql`).
- La seule requête qui joignait les deux schémas (organisations ouvertes aux agents IA,
  `createAiAccessReader`) est coupée en deux : adhésions dans `auth` sous `rmm`, réglage dans `rmm` sous
  `rmm_console_data`, recoupés en mémoire. Une écriture du parc et son entrée d'audit restent dans une même
  transaction, toutes deux sous `rmm_console_data`. Une écriture dans `auth` (compte, organisation,
  membre) et son audit sont désormais deux transactions, comme elles l'étaient déjà (Better Auth écrit
  par son propre pool).
- Appartenance à `rmm_data` plutôt que `GRANT` table par table (proposition de la contre-revue) : les
  migrations de rmm-server créent des tables après `db-roles`, et un `GRANT` manquant casserait la console
  en silence. Le code d'un déclencheur posé par rmm-server s'exécute alors avec les droits de `rmm_data`,
  qu'il a déjà : rien n'est gagné.
- `console-migrate` déplaçait de `rmm` vers `auth` les tables Better Auth d'une installation antérieure au
  schéma `auth` ; il n'a plus accès à `rmm`. `roles.sql` les déplace lui-même, avant de remettre le schéma
  à `rmm_data` (reconnues, depuis la révision du 24 décembre 2026, à une liste fermée ; une table présente
  dans les deux schémas arrête tout sans rien modifier). La première version les
  aurait remises à `rmm_data`, qui les gardait une fois déplacées : `roles.sql` rend maintenant à `rmm`
  tout le contenu de `auth`.
- Sans `RMM_DATA_DATABASE_URL` (développement, tests), la console reprend `DATABASE_URL`. Sur une
  installation dont les rôles sont posés par `roles.sql`, cette URL n'ouvre plus le schéma `rmm` : audit au
  journal structuré, liste d'IP par organisation en 503, accès des agents IA fermé (échec fermé).

Option écartée : rendre `rmm_server` non propriétaire (option 1 de cet ADR, sans `TRIGGER`, `CREATE` ni
DDL à l'exécution). rmm-server applique ses migrations à son démarrage : il faudrait un second rôle de
migration tenu par le même processus, ou un service de migration à part, pour un résultat équivalent.

## Test réel

`deploy/compose/postgres/test-roles.sh`, sur le serveur PostgreSQL de l'image du compose (cible `check`
du Dockerfile de Caddy, workflow `deploiement.yml`) : installation existante remise en ordre (schéma,
tables, séquences, fonction, type), refus de `rmm_server` sur `auth` (lecture, écriture, création,
`SET ROLE rmm`, suppression du schéma), accès de `rmm_server` au schéma `rmm` (lecture, écriture,
migration) et de la console aux tables qu'il crée, installation neuve, idempotence. Depuis la révision :
`rmm` refusé sur le schéma `rmm`, `rmm_console_data` refusé sur `auth`, tables Better Auth déplacées de
`rmm` vers `auth` et rendues à `rmm`, et le scénario de la contre-revue (étape 6) : un déclencheur posé par
`rmm_server` sur `rmm.audit_log`, déclenché par l'écriture d'audit de la console, tente de lire
`auth."user"`, d'écrire une session, de changer un rôle et de s'accorder `auth` ; rien n'aboutit. Côté
console, `rmm-schema.spec.ts` vérifie que chaque lecteur interroge le schéma `rmm` par le pool des tables
du parc et `auth` par l'autre. Le PostgreSQL des
jobs `seve test` ne permet pas de créer des rôles : ce test ne peut pas y tourner.

## Révision du 16 décembre 2026 (issue #149)

`roles.sql` tournait en superutilisateur avec le `search_path` par défaut (`"$user", public`), et
`rmm_data` avait le droit `CREATE` sur la base : rmm-server pouvait créer un schéma `postgres` et y poser
une fonction `lower(name)`, appelée en superutilisateur par le bloc des tables Better Auth (contournement de
l'isolement de `auth`, et superutilisateur de l'instance).

- `roles.sql` fige `search_path = pg_catalog, pg_temp` en tête (fonctions, opérateurs et types), qualifie
  ses appels `pg_catalog.` ; `apply-roles.sh` passe le même réglage en `PGOPTIONS`, comme `restaurer.sh`
  pour ses `psql` et `pg_restore` superutilisateur.
- `roles.sql` crée le schéma `rmm` au nom de `rmm_data` et retire à `rmm_data` le droit `CREATE` sur la
  base. PostgreSQL vérifie ce droit avant `IF NOT EXISTS` : rmm-server (`db.rs`) ne lance donc
  `CREATE SCHEMA` que si le schéma manque (base de développement, tests).
- Test réel : `test-roles.sh`, étape 7 (fonctions piégées dans `postgres`, `public` et par
  `ALTER DATABASE … SET search_path` ; aucune n'est appelée, `rmm_server` reste sans privilège et ne crée
  aucun schéma). Sans le `search_path` figé, l'étape échoue : « postgres.lower par postgres ».

## Révision du 24 décembre 2026 (issue #300)

`roles.sql` reconnaissait les tables Better Auth restées dans `rmm` à leurs colonnes en majuscules, critère
à la main de rmm-server : une table créée d'avance au nom d'une table que la prochaine console crée arrivait
dans `auth`, avec son déclencheur, exécuté ensuite sous le rôle `rmm`.

- Seules passent les onze tables que la console créait avant le schéma `auth` (ADR 0013). La liste est
  close : une table plus récente naît dans `auth` et ne doit jamais y être ajoutée. Une autre table à
  colonne en majuscules reste dans `rmm`, avec un avertissement.
- Une table de la liste qui porte autre chose que ce que `db:migrate` posait (déclencheur, règle, politique,
  contrainte CHECK, type ou collation hors `pg_catalog`, table typée, défaut ou index à expression,
  statistiques étendues, héritage, clé étrangère vers une table hors liste) arrête `roles.sql` sans rien
  modifier. Le contrôle suit un verrou exclusif de la table.
- Test réel : `test-roles.sh`, étape 10, et `roles-sql.spec.ts` (à chaque gate), qui joue le bloc de
  `roles.sql` sur les vraies tables de Better Auth.
- Non couvert : une table déjà arrivée dans `auth` par l'ancien critère n'est pas réexaminée.
- Non couvert : seule la forme d'une table déplacée est contrôlée, pas ses **données**. Un rmm-server
  compromis avant le tout premier `console-migrate` (aucune table historique dans `auth`) peut créer dans
  `rmm` une table `user` ou `account` conforme et déjà remplie, donc un compte à lui. Une fois les tables
  présentes dans `auth`, la même tentative arrête `roles.sql` (table dans les deux schémas).

## Limites

- `rmm` (la console) reste propriétaire de la base : il peut créer un schéma, écrire dans `public` et poser
  un `search_path` sur la base. Le `search_path` figé neutralise ces pièges pour `roles.sql` et la
  restauration, et chaque `psql` manuel en superutilisateur doit le figer aussi
  (`docs/exploitation/installation.md` § 5). Retirer la propriété de la base à `rmm` reste à décider.
- Une console compromise garde l'accès complet au schéma `rmm` (rôle `rmm_console_data`), et `rmm_data`,
  propriétaire des tables, peut toujours retirer le déclencheur d'ajout seul du journal d'audit.
- ~~Cluster Kubernetes (PostgreSQL managé) : rôles hors de ce dépôt ; appliquer `roles.sql` avec un
  compte d'administration de la base, puis donner à rmm-server l'URL du rôle `rmm_server` et à la console
  celle de `rmm_console_data` (`RMM_DATA_DATABASE_URL`).~~ Corrigé le 16 décembre 2026 : `roles.sql` ne
  s'applique pas à une base managée (pas de superutilisateur ; la production a un seul rôle pour
  rmm-server et la console, que `roles.sql` priverait de ses droits). Cette décision n'y est donc **pas
  appliquée** : rmm-server garde l'accès à `auth`. État, vérification en lecture seule et migration
  proposée vers les rôles de cet ADR, à décider par le commanditaire :
  `docs/exploitation/kubernetes-postgresql.md`.
- Les données du schéma `rmm` que la console lit restent écrites par rmm-server : un rmm-server
  compromis peut toujours y mentir (accès des agents IA, sessions IA, liste d'IP). Hors du périmètre des
  droits PostgreSQL.

## Révision du 24 décembre 2026 (issue #301)

`restaurer.sh` restaurait avec `pg_restore --username=postgres --role=rmm`, purgeait `auth.session` et
comptait `rmm.machines` sous `postgres`. Le nom qualifié et le `search_path` figé ne protègent pas de l'objet
lui-même : une vue ou une contrainte posée par un rmm-server compromis avant la sauvegarde s'y exécutait en
superutilisateur (`SET ROLE` n'y change rien, le code appelé en sort par `RESET ROLE`).

- `postgres` ne lit plus que le catalogue, avant la restauration. `pg_restore` et la purge des sessions se
  connectent en `rmm`, propriétaire de la base ; le comptage et la consigne finale, en `rmm_server`, après
  `db-roles`. Ces connexions passent par la socket locale du conteneur `db`, comme celles de `postgres`.
- Écarté : vérifier `relkind = 'r'` puis lire sous `postgres`. Une vraie table porte aussi du code (index
  sur expression, évalué par le planificateur) ; un rôle sans privilège couvre tous les cas.
- Test : `test-roles.sh`, étape 9 (vidage piégé, témoin avec l'ancienne méthode) ; ordre et rôles des
  sessions dans `deploy/backup/tests/run.sh`.
- ~~Limite : pendant la restauration, le schéma `rmm` et le schéma `auth` sont remplis par le même rôle `rmm`.
  Une contrainte piégée peut donc atteindre `auth` (pas le superutilisateur).~~ Levée le même jour (issue
  #368, ci-dessous). Un vidage postérieur à une
  compromission se relit avant d'être restauré (`docs/exploitation/sauvegarde.md` § 5).

## Révision du 24 décembre 2026 (issue #368)

Une contrainte `CHECK` du schéma `rmm`, évaluée en `rmm` par `pg_restore`, lisait les comptes et pouvait
laisser dans `public` une fonction `SECURITY DEFINER` que `roles.sql` ne retire pas.

- `restaurer.sh` applique `db-roles` sur la base encore vide, puis restaure en deux transactions : le schéma
  `rmm` en `rmm_server`, **avant** que `auth` existe ; ensuite `auth` et `public` en `rmm`. Le code du schéma
  `rmm` ne trouve aucun compte à lire et n'a aucun droit de créer dans `public` ou dans la base.
- Avant toute écriture, le sommaire du vidage est lu (`pg_restore --list`) : un objet de `public` ou
  de `auth` autre qu'une table et ses accessoires (séquence, contrainte, index, valeur par défaut) est refusé.
  Les tables de `public` restent admises : l'ADR 0013 en laisse dans les sauvegardes anciennes. Un schéma étranger est signalé et n'est pas restauré.
- Entre les deux transactions, le schéma `rmm` est refermé à `PUBLIC` et à `rmm` : une contrainte ou une valeur
  par défaut de `auth` ou `public` ne peut pas appeler une fonction de `rmm`.
- `pg_restore` s'arrête après le dernier objet demandé, avant les données de `rmm` : le reste du vidage est vidé
  dans le conteneur, sinon `age`, interrompu, ferait échouer la restauration d'une sauvegarde saine.
- Écarté : restaurer `auth` d'abord (piste de l'issue). Le résultat repose alors sur les seuls droits, les
  comptes étant déjà là quand le code du vidage s'exécute.
- Contrepartie : la restauration n'est plus une seule transaction. Un échec de la seconde laisse le parc sans
  les comptes ; la pile n'est pas démarrée et le script dit comment repartir d'une base vierge.
- Test : `test-roles.sh`, étape 11 (vidage piégé avec témoin, vidage sain comparé à sa source, vidage
  antérieur aux rôles).
