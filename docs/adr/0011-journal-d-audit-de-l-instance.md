# ADR 0011 — Journal d'audit de l'instance pour les actions de compte, hors organisation

- **Statut** : accepté
- **Date** : 2026-11-27
- **Exigences** : CDC S8 (toute action sensible est journalisée), C5 (journal d'audit cloisonné par
  organisation), §7.5 (cloisonnement dans la couche d'accès aux données, test C3).

## Contexte

`rmm.audit_log.organization_id` est `NOT NULL` (migration 0004) : chaque entrée appartient à une
organisation, et toute lecture filtre par l'organisation de la portée (C5). Or une partie des actions
sensibles n'a **pas** d'organisation : connexion et inscription, double authentification, changement
et réinitialisation de mot de passe, administration des utilisateurs par l'administrateur de
l'instance (plugin `admin` de Better Auth), refus d'un webhook non attribué, actions de compte de la
CLI. La console les décrit avec `organizationId: null` (`apps/console/server/lib/audit.ts`) ; faute de
place dans `rmm.audit_log`, son puits (`createRmmAuditSink`) les renvoie au journal structuré du
processus, et la CLI (`accountAudit`) n'a nulle part où les écrire. Elles ne sont donc pas dans le
journal d'audit consultable.

## Options

1. **Colonne `organization_id` nullable** dans `rmm.audit_log`, avec une contrainte (ex. `NULL`
   seulement pour les actions `auth.*`, `user.*`, `admin.*`). Une seule table, mais le cloisonnement
   du journal (C5) dépend alors de ce que chaque requête de lecture ne laisse jamais passer `NULL`
   (`organization_id = $1` l'exclut, un `OR organization_id IS NULL` ajouté un jour l'ouvrirait à
   toutes les organisations), et le méta-test C3 (« chaque table du schéma porte
   `organization_id` ») ne dit plus rien de ces lignes.
2. **Table distincte `rmm.instance_audit_log`**, sans `organization_id`, mêmes colonnes et mêmes
   contraintes que le journal d'organisation, en ajout seul, lue par un droit propre à l'instance.

## Décision

Option 2.

- `rmm.audit_log` ne change pas : `organization_id NOT NULL`, lecture au travers d'une `OrgScope`,
  C5 intact. Aucune requête d'organisation ne peut atteindre une ligne de l'instance : elle est dans
  une autre table.
- `rmm.instance_audit_log` (migration `0009_audit_instance`) : `actor_kind`, `actor_id`, `action`,
  `target_kind`, `target_id`, `outcome`, `source_ip`, `details`, `occurred_at` ; ajout seul (même
  déclencheur `rmm.audit_log_append_only`) ; la purge de rétention (`RMM_AUDIT_RETENTION_DAYS`) couvre
  les deux journaux.
- Écriture : `Database::record_instance_audit(acteur, ip, événement)`. Une action **dans** une
  organisation va toujours au journal de celle-ci, jamais ici.
- Lecture : `Database::list_instance_audit` exige un `InstanceAuditor`, qui ne se construit qu'à
  partir du rôle global `admin` d'un jeton vérifié (ou pour le système) — jamais d'une `OrgScope`.
  API : `GET /api/v1/instance/audit` (mêmes filtres et pagination que `GET /audit`), réservée à
  l'administrateur de l'instance ; tout rôle d'organisation, propriétaire compris, reçoit 403, refus
  audité dans son organisation.
- Test C3 : la table entre dans `INSTANCE_TABLES` du méta-test (`c3_etancheite.rs`), avec sa
  justification ; la route entre dans la matrice des droits (`roles.rs`, routes de l'instance) et
  dans le test HTTP (`c3_http.rs` : 403 pour le propriétaire d'une organisation).

## Test réel

`crates/server-core/src/db_tests.rs`, `une_action_de_compte_va_au_journal_de_l_instance_et_dans_aucune_organisation`
(PostgreSQL du job `rust-db`) : une connexion refusée est écrite au journal de l'instance, relue par
l'administrateur avec ses filtres, absente du journal d'une organisation ; la modification d'une ligne
échoue ; une entrée hors rétention est purgée. `roles.rs` et `c3_http.rs` : 403 pour chaque rôle
d'organisation, accès pour l'administrateur de l'instance.

## Conséquences

- **Console (suite à donner, hors de ce lot serveur)** : `createRmmAuditSink`
  (`apps/console/server/lib/rmm-schema.ts`) doit écrire les entrées sans organisation dans
  `rmm.instance_audit_log` (colonnes ci-dessus, sans `organization_id`) au lieu du journal
  structuré, et la CLI (`accountAudit`) de même ; la sonde de présence de la table s'applique à la
  nouvelle table. L'écran d'audit de l'instance, s'il est fait, lit `GET /api/v1/instance/audit`.
- Les actions de l'administrateur de l'instance qui ont **aussi** un effet dans les organisations
  (retrait d'une version d'agent) restent journalisées dans chaque organisation touchée, comme
  aujourd'hui.

## Révision du 7 décembre 2026 : refus, couverture et échec d'écriture (issues #24, #32)

- **`denied`** : tout refus d'autorisation de la console (statut 401 ou 403), quel que soit son code
  métier (`ONLY_OWNER_MANAGES_OWNERS`, `ORGANIZATION_NOT_ACTIVE`…), est écrit `denied` ; `failure` reste
  pour les autres échecs.
- **Couverture** : chaque chemin modifiant de Better Auth est décrit par `describeAuthAction`
  (`apps/console/server/lib/audit.ts`) ou déclaré sans audit avec sa raison (`UNAUDITED_MUTATING_PATHS`) ;
  un test parcourt les endpoints de l'instance et échoue sur un chemin non classé.
- **Échec d'écriture** (décision du commanditaire) : l'audit de la console est écrit après l'action de
  Better Auth, hors de sa transaction, que la bibliothèque ne partage pas. Pour une action
  d'administration de l'instance (`/admin/*`) réussie, un audit impossible rend une erreur 500
  `AUDIT_WRITE_FAILED` et l'échec est journalisé ; **l'action reste appliquée**. Les autres actions restent
  au mieux (journal du serveur). Les autres étapes du crochet (coupure des accès OAuth) s'exécutent
  quand même.
