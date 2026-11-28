# ADR 0012 — Suppression logique des machines : l'historique reste, l'inventaire part

- **Statut** : accepté
- **Date** : 2026-11-28
- **Exigences** : décision du commanditaire (« supprimer une machine ne doit plus effacer son
  historique ») ; CDC C4 (un agent, une organisation), S8 (journal d'audit), §7.5 (cloisonnement,
  test C3).

## Contexte

`Database::delete_machine` faisait un `DELETE FROM rmm.machines`. Les clés étrangères en cascade
emportaient l'historique : résultats d'exécution (`0003_commandes`), cibles de déploiement et
correctifs en attente (`0005_paquets`), cibles de campagne d'agent (`0007_mises_a_jour_agent`),
inventaire et logiciels (`0001_parc`). Seul le journal d'audit restait, sans nom d'hôte lisible
ailleurs que dans l'entrée d'enrôlement.

## Décision

Migration `0011_machines_suppression_logique` : colonne `rmm.machines.deleted_at`.

1. **La machine retirée quitte le parc.** Toutes les lectures et écritures du parc filtrent
   `deleted_at IS NULL` dans la couche d'accès aux données : détail (404), liste, recherche,
   compteurs de groupe, choix des cibles d'un ordre, d'un déploiement ou d'une campagne, candidats du
   planificateur, désactivation, changement de groupe ou d'organisation, état de connexion,
   inventaire. La passerelle la traite **comme un agent inconnu** (`lookup_agent` ne la voit plus) :
   reconnexion sans jeton refusée (`enrollment_refused`), sans entrée `agent.connect` refusée. Sa
   session en cours est coupée par l'API, comme avant (`hub.disconnect` et sessions du relais).
2. **L'historique reste, sous le nom d'hôte.** La ligne de `rmm.machines` est gardée (nom d'hôte,
   système, version d'agent) : résultats d'exécution, états dans les déploiements et campagnes, audit
   restent lisibles. Les DTO d'historique (`ExecutionResultDto`, `DeploymentTargetDto`,
   `CampaignTargetDto`) portent `machine_deleted` ; la console marque ces lignes « Supprimé ».
3. **Ce qui était en cours est clos**, dans la transaction du retrait : résultats `pending`/`running`,
   cibles de déploiement `pending`/`running` et cibles de campagne en attente ou en vol passent
   `cancelled`, motif « machine retirée du parc », jetons de téléchargement effacés. Le déploiement le
   consigne à son journal et recalcule son état ; la campagne s'achève s'il ne lui reste rien. Sans
   cela, ces ordres attendraient une machine qui ne reviendra pas.
4. **L'inventaire détaillé est purgé** (instantané `machine_inventories`, `machine_software`,
   `machine_pending_updates`, utilisateurs connectés, adresses, fonctions annoncées). Raisons :
   - c'est un **état courant**, pas un historique : il décrit le poste tel qu'il était à la dernière
     collecte, et ne sert qu'à administrer une machine du parc ;
   - il porte des **données personnelles** (comptes connectés, adresses IP, logiciels d'un poste
     nominatif) : minimisation, rien ne justifie de les garder pour une machine retirée ;
   - le garder obligerait chaque recherche de logiciel ou de correctif à exclure les machines
     retirées, une condition de plus à ne jamais oublier.
   Ce qui sert l'historique (nom d'hôte, système, version de l'agent) reste sur la ligne de la machine.
5. **Réenrôlement : une nouvelle machine, jamais une réactivation.** L'unicité de `agent_id` devient
   un index unique partiel `WHERE deleted_at IS NULL` : **une seule machine active par clé d'agent**
   (C4 tient). Le même poste, même clé, enrôlé par un jeton après le retrait, crée une nouvelle ligne
   (nouvel identifiant, groupe et organisation **du jeton**) ; l'ancienne garde son historique.
   Réactiver l'ancienne ligne aurait déplacé son historique dans l'organisation du jeton, qui peut
   être une autre : fuite entre organisations (C3) et historique réécrit. Les gardes « l'agent
   n'écrit que sur sa machine » excluent les machines retirées : le nouvel agent, qui a la même clé,
   n'écrit rien dans l'historique de l'ancienne. L'agent efface son jeton après son premier
   enrôlement : il ne revient pas seul, il faut lui donner un nouveau jeton.
6. **Groupes.** `group_id` peut être NULL pour une machine retirée seulement (contrainte
   `machines_group_unless_deleted`). Un groupe dont il ne reste que des machines retirées compte
   0 machine et reste supprimable : `delete_group` détache d'abord ces machines (la clé étrangère
   composite, `MATCH SIMPLE`, n'est pas vérifiée quand `group_id` est NULL).

Retour arrière de la migration : les machines retirées sont alors supprimées pour de bon (avec leur
historique, par cascade), comme avant ; l'unicité absolue de `agent_id` est rétablie.

## Options écartées

- **Garder l'inventaire** : écarté pour les raisons du point 4.
- **Réactiver la machine au réenrôlement** : écarté (point 5), sauf à le restreindre à la même
  organisation, ce qui ferait dépendre l'identité de la machine du jeton présenté.
- **Archiver l'historique dans des tables à part** au moment du retrait : plus de code, plus de
  tables à couvrir par C3, pour le même résultat.

## Test réel

PostgreSQL du job `rust-db` :
- `crates/server-core/tests/db_suppression.rs` : retrait (listes, compte, recherche, compteur de
  groupe, détail en 404, inventaire et logiciels purgés, historique d'exécution, cible de déploiement
  et de campagne lisibles et closes, journal du déploiement, campagne achevée, plus aucune cible
  nouvelle, agent inconnu, audit, groupe supprimable) ; réenrôlement (nouvelle machine, ancienne
  intacte, aucune écriture du nouvel agent sur l'ancienne, une seule machine active par clé) ;
- `crates/server-core/tests/c3_etancheite.rs` : machine retirée de B, réenrôlée par un jeton de A ;
- `crates/server-gateway/tests/handshake.rs` : refus comme un inconnu, puis réenrôlement ;
- `crates/server-api/tests/machine_desactivee.rs` : routes du parc en 404, historique par l'API.

Console : `tests/component/deployments.spec.ts` (déploiement, campagne), `device-detail.spec.ts`
(dialogue de suppression), `tests/unit/execution-live.spec.ts` (exécution).
