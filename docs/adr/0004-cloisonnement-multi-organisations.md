# ADR 0004 — Cloisonnement multi-organisations : base unique, filtrage dans la couche d'accès (D4)

- Statut : accepté
- Date : 27/11/2026
- Portée : toutes les ressources du parc (CDC §7.5, S7, C1 à C5, annexe C.7)

## Contexte

Un MSP gère des clients concurrents entre eux : une fuite inter-clients est une rupture de contrat (§7.5).
L'organisation Better Auth est l'unité de cloisonnement. Le CDC laisse au jalon 0 le choix entre une **base
unique avec filtrage applicatif** (penchant) et un **schéma PostgreSQL par organisation**, avec C2 et C3
comme contreparties non négociables de la première.

Décisions déjà prises par ailleurs : une instance + PostgreSQL (N4) ; les tables de Better Auth vivent dans
le schéma `public`, migrées par la console ; **les tables du parc vivent dans le schéma `rmm`, migrées par
les services Rust**, sans clé étrangère vers Better Auth (l'organisation est un identifiant texte).

## Options

1. **Base unique, colonne `organization_id` partout, filtrage dans la couche d'accès.** Une seule série de
   migrations ; les organisations se créent à chaud sans DDL. Le risque : une requête qui oublie le filtre.
2. **Un schéma par organisation.** Garantie structurelle plus forte, mais : DDL à chaque création de client
   (créée à chaud par Better Auth, hors des services Rust), N séries de migrations à appliquer et à annuler
   (E2), requêtes inter-organisations (audit de l'instance, purge de rétention, recherche d'un agent par son
   identité à la connexion) qui deviennent des boucles sur des schémas, `search_path` à gérer par connexion
   du pool. Disproportionné pour ~100 agents (§7.2).

## Décision

**Option 1**, avec des contreparties qui rendent l'oubli du filtre impossible ou visible :

- **C1/C2, par le typage.** Toute fonction qui lit ou écrit une ressource d'organisation exige une
  `OrgScope`. Ses champs sont privés ; elle ne s'obtient que par `OrgScope::from_verified_claims(org, user,
  role)` (couche API, après vérification du jeton), `OrgScope::system_for(org, raison)` (système, CLI : E8)
  ou l'authentification d'un agent (`authenticate_agent`, `enroll_agent`). Le pool n'est pas exposé hors du
  crate. **Une requête sans organisation ne compile pas** : deux doctests `compile_fail` le vérifient
  (`src/scope.rs`).
- **Filtre dans la requête elle-même.** Chaque requête porte `WHERE organization_id = $1 AND id = $2` ;
  aucune ressource n'est lue puis filtrée en Rust. Une ressource d'une autre organisation donne `NotFound`,
  jamais `Forbidden` (qui confirmerait son existence).
- **Garde-fous en base.** Chaque table porte `organization_id` ; les tables filles le répètent et le lient au
  parent par une **clé étrangère composite** `(organization_id, parent_id)` : une machine ne peut pas être
  rangée dans le groupe d'une autre organisation, un jeton ne peut pas viser un groupe d'une autre
  organisation, un résultat ne peut pas pendre à l'ordre d'une autre organisation, même par erreur de code.
  L'identité d'agent est unique dans toute la base (C4).
- **C3, exécuté à chaque CI** (job `rust-db`) : `crates/server-core/tests/c3_etancheite.rs`. Deux
  organisations A et B, une ressource de chaque type dans B ; avec la portée de A, par identifiant direct,
  chaque lecture, liste, mise à jour et suppression échoue ou ne voit rien, y compris côté agent (un agent
  de A ne peut pas écrire les résultats d'un ordre de B) ; puis on vérifie que B est intact.
- **Méta-test** (même fichier) : il interroge `information_schema.columns` et échoue si l'ensemble des tables
  du schéma `rmm` qui portent `organization_id` diffère de la liste couverte par C3, ou si une table du
  schéma n'a pas cette colonne. Ajouter une table oblige à l'ajouter au test.
- **C4.** Le changement d'organisation d'une machine est une fonction dédiée (`transfer_machine`) qui exige
  une portée dans **chacune** des deux organisations et écrit une entrée d'audit dans les deux, dans la même
  transaction ; l'inventaire suit la machine (clé étrangère `ON UPDATE CASCADE`), l'historique d'exécution
  reste à l'organisation d'origine.
- **C5.** Le journal d'audit porte `organization_id` et se lit par la même couche (`list_audit(scope, …)`).

Points d'entrée **sans** portée, chacun justifié et limité : l'enrôlement (le secret du jeton désigne
l'organisation), l'authentification d'un agent (son identité cryptographique désigne l'organisation), la
purge de rétention de l'audit (suppression par âge, ne rend aucune donnée) et l'introspection du schéma
pour le méta-test. Il n'existe pas de portée « toutes organisations ».

## Preuve

Le test C3 et le méta-test tournent dans le job `rust-db` de `.seve/workflows/checks.yml` à chaque
`seve test`, à chaque land et sur la PR vers `main`. Premier run vert : `r_4i3jc7l8henpdrws` (Sève, tâche
`t_mwy6er5yam9g`) — `c3_l_organisation_a_ne_voit_ni_ne_modifie_aucune_ressource_de_b ... ok`,
`c3_meta_toute_table_avec_organization_id_est_couverte_par_le_test ... ok`, avec les 10 tables du schéma
`rmm`. Ce même run a aussi attrapé un vrai défaut : la suppression d'un groupe non vide rendait une erreur
de base brute (code PostgreSQL `23001`, `restrict_violation`) au lieu d'un conflit typé.

## Conséquences

- Tout nouveau dépôt suit le même gabarit (portée exigée, filtre dans la requête, `NotFound`), et toute
  nouvelle table entre dans C3, sinon le méta-test échoue.
- Les droits (« ce rôle peut-il ? ») restent une décision distincte, au point unique `authz::decide`, appelée
  par la couche API (`OrgScope::require`) : le cloisonnement ne dépend pas des droits, et C3 le vérifie avec
  des rôles élevés.
- Si un jour une garantie plus forte est exigée, la sécurité au niveau des lignes de PostgreSQL (RLS, avec
  l'organisation posée par `SET LOCAL` dans chaque transaction) peut s'ajouter sans changer de modèle ; elle
  n'est pas retenue aujourd'hui (complexité de pool, et le rôle des jobs n'est pas superutilisateur).
