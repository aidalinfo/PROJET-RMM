# ADR 0034 — Conservation : purges automatiques et suppression à J+30 après la fin de contrat

- **Statut :** proposée (à trancher par le commanditaire : point « Écart » ci-dessous)
- **Date :** 18 décembre 2026
- **Points du CDC :** S8, §7.5 ; issue #234 ; s'appuie sur les ADR 0011 (journal de l'instance), 0013 et
  0031 (schémas et rôles PostgreSQL)

## Contexte

Les pages juridiques promettent : comptes effacés à la fin du contrat, historique gardé un an, puis
effacement automatique. Avant ce lot, rmm-server purgeait l'historique (S8) mais rien ne posait de fin de
contrat, et rien ne supprimait une organisation, ses membres ni ses comptes. L'issue #234 demande que tout
soit fait par l'application : date de fin de contrat posée à la résiliation, suppression effective à J+30,
historique à 1 an, mode test, journal de l'instance, durées configurables, sans jamais toucher à la
facturation.

L'issue précise « le planificateur existant exécute tout ». Or le planificateur est dans rmm-server, et
**rmm-server n'a aucun droit sur le schéma `auth`** de Better Auth (ADR 0031, rôle `rmm_server`) : il ne
peut supprimer ni une organisation, ni un membre, ni un compte.

## Options

1. **Tout dans rmm-server** : rendre au rôle `rmm_server` des droits de suppression sur `auth`. Annule la
   protection de l'ADR 0031 (un rmm-server compromis, exposé à tout le parc, effacerait les comptes).
2. **Tout dans la console** : lui donner la suppression des tables du parc. Le rôle `rmm_console_data` le
   permettrait, mais la console dupliquerait la connaissance des 29 tables du parc, de leurs cascades et
   du dépôt de paquets, que rmm-server tient déjà (méta-test C3).
3. **Deux étapes reliées par une table** (`rmm.organization_contracts`) : chaque processus supprime ce qu'il
   possède. rmm-server, à l'échéance, supprime les données du parc et pose `data_purged_at` ; la console,
   ensuite, supprime l'organisation et les comptes et pose `accounts_purged_at`.

## Décision proposée

Option 3. Les rôles de l'ADR 0031 restent inchangés.

- **Résiliation** par l'opérateur (`console-admin org end-contract`), auditée au journal de l'instance ;
  l'organisation interne est refusée. Fermeture immédiate : la console refuse de la rendre active et ferme
  ses pages (`ORGANIZATION_CLOSED`) ; l'API Rust répond `403 organization_closed`. Annulable tant que
  `data_purged_at` est vide.
- **rmm-server** (`server-tasks/src/conservation.rs`), au démarrage puis toutes les heures : purge de
  l'historique (sept règles), puis des organisations échues, une transaction par organisation
  (`SELECT … FOR UPDATE` : deux passages simultanés n'en suppriment qu'un), puis des fichiers de paquets
  devenus orphelins.
- **Console** (`server/plugins/conservation.ts`), au démarrage puis toutes les heures, sous verrou
  consultatif PostgreSQL : sessions et vérifications expirées, puis organisations dont le parc est
  supprimé. Comptes gardés : membre d'une autre organisation, administrateur de l'instance, porteur d'un
  client Stripe. Le client Stripe de l'organisation est copié dans `organization_contracts` avant sa
  suppression.
- **Facturation** : `subscription`, `billingEvent` et `stripeCustomerId` ne sont jamais supprimés
  (exclus par nom dans la console, absents des tables du parc).
- **Une règle = un prédicat** : la suppression et le comptage du mode test utilisent la même requête
  (`HistoryRule`, `RMM_RETENTION_DRY_RUN`). Le mode test est une simulation pure : `count(*)` dans une
  transaction en lecture seule, sans verrou de ligne ni écriture (relecture de la PR #235).
- **Garde-fous de couverture** : méta-test Rust (`ORGANIZATION_TABLES` + tables gardées = toutes les
  tables à `organization_id`) et méta-test console (`AUTH_TABLE_FATES` = toutes les tables de `auth`).
  Une table ajoutée sans règle fait échouer la CI.

## Exception : contrat signé d'une structure (issue #253, 19/12/2026)

Le contrat signé et sa preuve de signature (table `structureContractArchive`, sort `archive`) ne sont **pas**
supprimés à J+30 : ils sont conservés 5 ans après la fin du contrat (ADR 0036, décision 10), puis supprimés par la
purge de la console.

## Écart à trancher

L'issue demande un seul planificateur. Cette décision en fait deux (rmm-server et la console), pour ne pas
rendre à rmm-server de droits sur `auth`. Si le commanditaire préfère l'option 1, la table et les deux
fonctions de suppression restent valables ; seul l'appel de la partie console migrerait dans rmm-server.

## Test réel

- `crates/server-core/tests/db_fin_de_contrat.rs` (PostgreSQL réel) : rien à J+29, tout à J+30, idempotence
  (une seule entrée d'audit), mode test sans suppression, annulation.
- `crates/server-core/tests/c3_etancheite.rs` : la suppression de B laisse A intacte, y compris
  l'historique que A garde sur une machine transférée vers B (issue #302) ; une organisation résiliée ne
  reçoit plus de machine.
- `apps/console/tests/integration/conservation.spec.ts` : résiliation, fermeture, suppression de
  l'organisation et des comptes, comptes gardés, facturation intacte, mode test, idempotence.

## Conséquences

- Pendant les 30 jours, le parc d'une organisation résiliée continue de tourner (agents connectés, tâches
  planifiées), ce qui garde la résiliation annulable. À la suppression, le planificateur coupe les
  sessions encore ouvertes des agents de l'organisation ; une session dont la machine a disparu (purge
  par une autre instance) se coupe d'elle-même à sa mise à jour de présence suivante (au plus 60 s) ; la
  reconnexion est refusée (issue #308).
- L'historique d'une machine transférée (résultats d'exécution, cibles de déploiement et de campagne)
  reste à l'organisation d'origine sans clé vers la machine (migration 0030, issue #302) : la suppression
  de l'organisation d'arrivée ne l'emporte plus par cascade. Les résultats d'exécution et les cibles de
  déploiement partent avec la rétention de l'historique ; les cibles de campagne restent avec leur campagne,
  qu'aucune règle de l'historique ne supprime, et partent à la fin de contrat de l'organisation d'origine.
- Les sauvegardes gardent les données supprimées 14 jours de plus (`RMM_BACKUP_KEEP`, une par jour).
- Procédure d'exploitation : `docs/exploitation/conservation.md`.
