# ADR 0026 — Fonctionnalités activables par organisation

- **Statut :** acceptée
- **Date :** 2 décembre 2026
- **Tâche Sève :** `t_mx5ro1olkgra`
- **Points du CDC :** §4.3 mécanisme 4 (point de décision unique des droits), S8 (journalisation),
  S10 (droits), C5 et §7.5 (cloisonnement, test C3)

## Contexte

Le commanditaire veut pouvoir, organisation par organisation, activer ou couper des fonctionnalités :
prise en main à distance, terminal (shell), scripts, fichiers, et aussi paquets et correctifs, journaux
d'événements. Aujourd'hui seul le rôle du membre décide ([`decide`], `crates/server-core/src/authz.rs`) :
une organisation qui ne veut pas de terminal n'a d'autre moyen que de rétrograder ses techniciens, ce
qui leur retire aussi le reste.

## Options

1. **Vérifier un réglage dans chaque route concernée.** Écarté : une vingtaine de routes (console et
   serveur MCP), et chaque route oubliée est une fonctionnalité qui reste ouverte. Le CDC veut un seul
   point de décision.
2. **Mélanger l'organisation dans [`decide`].** Écarté : `decide` est une table pure des rôles, éprouvée
   exhaustivement ; y faire entrer une lecture en base la rendrait asynchrone et partielle.
3. **Poser les interrupteurs sur la portée, et les exiger dans `OrgScope::can` (retenu).**

## Décision

- **Six interrupteurs** (`OrgFeature`, `crates/server-core/src/features.rs`), chacun coupe des
  capacités : prise en main (`remote_control`) ; terminal (`open_terminal`) ; scripts et commandes
  (`run_commands`, `manage_scripts`) ; fichiers (`transfer_files`) ; paquets et correctifs
  (`manage_packages`, `install_patches`) ; journaux d'événements (`read_event_logs`,
  `read_security_log`). La correspondance est un `match` exhaustif sans joker : toute nouvelle capacité
  oblige à dire si un interrupteur la coupe. Les capacités de gestion (membres, enrôlement, réglages,
  audit…) ne dépendent d'aucun interrupteur : un owner peut toujours rallumer ce qu'il a coupé.
- **Tout activé par défaut.** Table `rmm.org_features` (migration 0022), une ligne par organisation ;
  l'absence de ligne vaut « tout activé », les organisations existantes ne perdent rien.
- **Point de décision.** La chaîne d'authentification (console et serveur MCP) relit les interrupteurs à
  chaque requête, juste après la liste d'IP, et les pose sur la portée (`OrgScope::with_features`).
  `OrgScope::can` exige le rôle **et** l'interrupteur, pour tous les rôles, owner compris. Tout ce qui
  passait par `can` suit sans changement : `Ctx::require`, les capacités de `GET /me` (la console masque
  donc les actions), `orgs_list` et les outils du serveur MCP, les deux décisions directes
  (`eventlogs`, `deployments`). La portée système (planificateur, CLI) n'est pas concernée : ce qui est
  déjà programmé (déploiement en cours) se termine, rien de nouveau ne peut être lancé.
- **Arrêter reste permis (#57, décision du commanditaire du 07/12/2026).** Couper une fonctionnalité
  empêche de lancer, jamais d'arrêter. Annuler une exécution (`POST /executions/{id}/cancel`) ou un
  déploiement (`POST /deployments/{id}/cancel`), lire et arrêter les demandes d'agents IA
  (`GET /ai-actions`, `GET /ai-actions/{id}`, `POST /ai-actions/{id}/stop`) se décident **sur le rôle
  seul** (`OrgScope::can_by_role`, marqueur `need::StopCommands`), interrupteur ignoré. Rien n'est
  annulé d'office à la coupure : un déploiement programmé reste annulable par qui en a le rôle.
- **Refus distinct.** Un rôle qui aurait la capacité reçoit `403 feature_disabled`, et non `forbidden` :
  la console dit « désactivée pour l'organisation » plutôt que « votre rôle ne permet pas ». Le refus est
  audité (`authz.denied`, avec `feature`).
- **Changement.** `GET /features` (tout membre), `PUT /features` (nouvelle capacité `manage_features`,
  owner et admin), corps complet ; audité `org_features.update` avec les valeurs avant et après.
- **Sessions ouvertes.** Couper prise en main, terminal ou fichiers ferme aussitôt les sessions de cette
  nature de l'organisation dans le relais (`Relay::close_org_sessions`), et pour la prise en main le
  dépannage visuel des agents IA. Commandes, paquets et journaux n'ont pas de session : le refus suffit.
- **Historique conservé.** Exécutions passées, enregistrements de terminal et journal d'audit restent
  lisibles : ils dépendent de `view_machines` et `view_audit`, qu'aucun interrupteur ne coupe.

## Limites

- **Contrôle côté serveur seulement.** L'agent ne connaît pas les interrupteurs : il obéit au serveur,
  qui ne lui envoie plus d'ordre de la fonctionnalité coupée. Les faire porter jusqu'à l'agent (défense
  en profondeur contre un serveur compromis) serait un autre chantier.
- **Une lecture en base par requête** (clé primaire). Négligeable devant la vérification de la liste
  d'IP, faite au même endroit ; un cache n'en vaudrait pas la complexité ni le délai d'application.

## Test réel

- `crates/server-core/src/features.rs`, `scope.rs` : chaque interrupteur coupe ses capacités et elles
  seules, l'owner compris, jamais la portée système ni la gestion.
- `crates/server-api/tests/fonctionnalites.rs` : défaut tout activé, refus `feature_disabled` à tous les
  rôles, `forbidden` conservé pour un refus du rôle, `GET /me`, droits du `PUT`, audit, fermeture d'une
  session terminal ouverte, serveur MCP (`orgs_list` et refus d'un outil).
- `crates/server-relay/src/tests.rs` : `close_org_sessions` ne ferme que la nature et l'organisation
  visées.
- Test C3 : `org_features` dans `c3_etancheite.rs` (base) et `c3_http.rs` (routes).

[`decide`]: ../../crates/server-core/src/authz.rs
