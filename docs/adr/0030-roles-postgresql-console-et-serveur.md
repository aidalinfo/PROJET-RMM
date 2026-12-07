# ADR 0030 — Rôles PostgreSQL distincts pour la console et rmm-server

- **Statut :** acceptée
- **Date :** 7 décembre 2026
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
- `rmm` (console) reste propriétaire de la base et du schéma `auth`, et devient membre de `rmm_data`.
- `rmm_server` (rmm-server) est membre de `rmm_data` seulement, et chaque session agit en `rmm_data`
  (`ALTER ROLE rmm_server SET role = 'rmm_data'`) : les tables que créent ses migrations appartiennent à
  `rmm_data`, donc restent accessibles à la console, sans rien changer au code Rust.
- `postgres/roles.sql`, idempotent, est appliqué en superutilisateur par le service `db-roles` à chaque
  `docker compose up`, avant rmm-server et `console-migrate`. Il traite aussi une installation existante
  (tout au nom de `rmm`) et une base restaurée (`pg_restore --no-owner --role=rmm`).
- Nouveau secret `RMM_DB_SERVER_PASSWORD` : `generate-secrets.sh` l'ajoute à un `.env` existant,
  `restaurer.sh` à une configuration restaurée qui ne l'a pas.

## Test réel

`deploy/compose/postgres/test-roles.sh`, sur le serveur PostgreSQL de l'image du compose (cible `check`
du Dockerfile de Caddy, workflow `deploiement.yml`) : installation existante remise en ordre (schéma,
tables, séquences, fonction, type), refus de `rmm_server` sur `auth` (lecture, écriture, création,
`SET ROLE rmm`, suppression du schéma), accès de `rmm_server` au schéma `rmm` (lecture, écriture,
migration) et de la console aux tables qu'il crée, installation neuve, idempotence. Le PostgreSQL des
jobs `seve test` ne permet pas de créer des rôles : ce test ne peut pas y tourner.

## Limites

- Une console compromise garde l'accès complet au schéma `rmm` (option 1 non retenue), et `rmm_data`,
  propriétaire des tables, peut toujours retirer le déclencheur d'ajout seul du journal d'audit.
- Cluster Kubernetes (PostgreSQL managé) : rôles hors de ce dépôt ; appliquer `roles.sql` avec un
  compte d'administration de la base, puis donner à rmm-server l'URL du rôle `rmm_server`.
